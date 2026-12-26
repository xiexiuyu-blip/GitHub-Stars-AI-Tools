//! 只沿能力词紧邻的谓语查找否定。遇到别的主语、宾语或连接词就停止。

fn before_target(before: &str) -> bool {
    let mut words = before.split_ascii_whitespace().rev();
    for word in words.by_ref().take(7) {
        match word {
            "no" | "without" | "not" | "never" | "cannot" | "lack" | "lacks" | "lacking"
            | "excluding" | "missing" | "removed" | "unsupported" | "unavailable" | "fails" => {
                return true
            }
            // 归一化将 can't、doesn't 等拆成两个词。
            "t" => {
                return matches!(
                    words.next(),
                    Some(
                        "can"
                            | "doesn"
                            | "don"
                            | "isn"
                            | "aren"
                            | "won"
                            | "hasn"
                            | "haven"
                            | "didn"
                            | "couldn"
                    )
                )
            }
            "a" | "an" | "the" | "any" | "on" | "for" | "with" | "in" | "to" | "of" | "working"
            | "functional" | "officially" | "currently" | "yet" | "longer" | "fully"
            | "natively" | "native" | "built" | "built_in" | "have" | "include" | "provide"
            | "offer" | "feature" | "support" | "supports" | "run" | "runs" | "running"
            | "work" | "works" | "use" | "usable" | "available" | "supported" | "compatible"
            | "able" | "allow" | "enable" => continue,
            _ => {
                // 中文没有空格分词，匹配紧邻目标的谓语或介词。
                let prefix = word
                    .strip_suffix('在')
                    .or_else(|| word.strip_suffix("运行于"))
                    .unwrap_or(word);
                return [
                    "无",
                    "没有",
                    "缺少",
                    "不含",
                    "不具备",
                    "不包含",
                    "不支持",
                    "未支持",
                    "不兼容",
                    "不适用",
                    "未实现",
                    "未提供",
                    "不提供",
                    "无法",
                    "不可",
                    "不能",
                    "并非",
                    "不再",
                    "禁止",
                    "暂不",
                    "不",
                ]
                .iter()
                .any(|p| prefix.ends_with(p));
            }
        }
    }
    false
}

fn after_target(after: &str) -> bool {
    let mut rest = after.trim_start();
    for noun in ["模式", "功能", "支持", "运行", "使用", "版本"] {
        if let Some(tail) = rest.strip_prefix(noun) {
            rest = tail.trim_start();
            break;
        }
    }
    if [
        "不支持",
        "暂不支持",
        "尚不支持",
        "未支持",
        "不兼容",
        "不可用",
        "暂不可用",
        "尚不可用",
        "无法运行",
        "不能运行",
        "尚未实现",
        "未实现",
        "未提供",
        "不提供",
        "已移除",
        "不再支持",
    ]
    .iter()
    .any(|v| rest.starts_with(v))
    {
        return true;
    }
    let mut words = rest.split_ascii_whitespace().peekable();
    if matches!(
        words.peek(),
        Some(&("mode" | "support" | "feature" | "version"))
    ) {
        words.next();
    }
    for word in words.by_ref().take(6) {
        match word {
            "unsupported" | "unavailable" | "missing" | "removed" | "disabled" => return true,
            "is" | "are" | "was" | "has" | "been" | "does" | "do" | "currently" | "still" => {
                continue
            }
            "no" => return words.next() == Some("longer"),
            "cannot" | "not" | "never" | "isn" | "aren" | "doesn" | "don" | "won" | "can" => {
                if matches!(word, "isn" | "aren" | "doesn" | "don" | "won" | "can")
                    && words.next() != Some("t")
                {
                    return false;
                }
                let predicate = words.find(|w| {
                    !matches!(
                        *w,
                        "currently" | "yet" | "fully" | "be" | "been" | "being" | "officially"
                    )
                });
                return matches!(
                    predicate,
                    Some(
                        "supported"
                            | "available"
                            | "included"
                            | "implemented"
                            | "provided"
                            | "offered"
                            | "enabled"
                            | "compatible"
                            | "present"
                            | "possible"
                            | "usable"
                            | "functional"
                            | "run"
                            | "work"
                            | "working"
                            | "used"
                            | "exist"
                    )
                );
            }
            _ => return false,
        }
    }
    false
}
pub(super) fn denied(before: &str, after: &str) -> bool {
    before_target(before) || after_target(after)
}

fn matches_scope(s: &str, names: &[&str], negative: bool) -> bool {
    names.iter().any(|name| {
        s.match_indices(name)
            .any(|(i, _)| denied(&s[..i], &s[i + name.len()..]) == negative)
    })
}

pub(super) fn negated(s: &str, names: &[&str]) -> bool {
    matches_scope(s, names, true)
}
pub(super) fn asserted(s: &str, names: &[&str]) -> bool {
    matches_scope(s, names, false)
}

// “需要联网”与“支持离线”方向相反。否定可以限定网络名词，也可以限定 required。
pub(super) fn needs_internet(s: &str) -> Option<bool> {
    for subject in [
        " internet connection ",
        " network connection ",
        " internet ",
    ] {
        for (i, _) in s.match_indices(subject) {
            let tail = &s[i + subject.len()..];
            let predicate = tail.strip_prefix("is ").unwrap_or(tail);
            let denied = predicate
                .strip_prefix("not ")
                .or_else(|| predicate.strip_prefix("isn t "));
            if ["required ", "needed "]
                .iter()
                .any(|term| denied.unwrap_or(predicate).starts_with(term))
            {
                return Some(!s[..i].ends_with(" no") && denied.is_none());
            }
        }
    }
    None
}

// 在标点分句和去符号之前识别 Markdown 待办。保留有序列表编号及引用标记。
pub(super) fn pending_task(line: &str, parent: &mut Option<usize>) -> bool {
    let mut rest = line;
    while let Some(quoted) = rest.trim_start().strip_prefix('>') {
        rest = quoted;
    }
    let content = rest.trim_start();
    let indent = rest.len() - content.len();
    if content.is_empty() {
        *parent = None;
        return false;
    }
    if parent.is_some_and(|level| indent > level) {
        return true;
    }
    *parent = None;
    let marker = content.trim_start_matches(|c: char| c.is_ascii_digit());
    let bullet = if marker.len() != content.len() {
        marker.strip_prefix(['.', ')'])
    } else {
        content.strip_prefix(['-', '*', '+'])
    };
    let item = bullet
        .filter(|s| s.starts_with(char::is_whitespace))
        .unwrap_or(content)
        .trim_start();
    let pending = item
        .strip_prefix('[')
        .and_then(|s| s.split_once(']'))
        .is_some_and(|(mark, _)| !mark.is_empty() && mark.trim().is_empty());
    if pending {
        *parent = Some(indent)
    }
    pending
}

// 排除词的对象是项目本身。免除依赖、与其他工具比较、引用文档都不能直接判为冲突。
pub(super) fn excluded_property(before: &str, after: &str, term: &str) -> bool {
    let prefix = before
        .strip_suffix(" the")
        .or_else(|| before.strip_suffix(" an"))
        .or_else(|| before.strip_suffix(" a"))
        .unwrap_or(before);
    if denied(before, after)
        || after.starts_with("free ")
        || [
            " alternative to",
            " instead of",
            " unlike",
            " replace",
            " replaces",
            " replacing",
            " replacement for",
            " free of",
            " no need for",
            " without needing",
            " does not require",
            " doesn t require",
            "无需",
            "无须",
            "不用",
            "不需要",
            "免",
            "零",
            "替代",
            "不同于",
        ]
        .iter()
        .any(|v| prefix.ends_with(v))
    {
        return false;
    }
    if matches!(
        term.to_ascii_lowercase().as_str(),
        "paper" | "tutorial" | "awesome-list"
    ) {
        let subject = before.trim();
        return [
            "a",
            "an",
            "this",
            "this is a",
            "this is an",
            "this project is a",
            "this project is an",
            "this repository is a",
            "this repository is an",
        ]
        .iter()
        .any(|p| {
            subject == *p
                || subject.strip_prefix(p).is_some_and(|s| {
                    s.starts_with(' ')
                        && s.split_whitespace().all(|word| {
                            matches!(
                                word,
                                "research"
                                    | "technical"
                                    | "step"
                                    | "by"
                                    | "practical"
                                    | "curated"
                                    | "short"
                                    | "interactive"
                                    | "beginner"
                                    | "only"
                            )
                        })
                })
        }) || subject.is_empty()
            && (after.starts_with("only ")
                || after.starts_with("of ")
                || after.starts_with("for "));
    }
    true
}
