//! 每次只核对一个有界分句。提及、计划和矛盾说法不能用来证明已经支持。
use super::{Check, Project, MAYBE, NO, YES};
mod scope;
use scope::{asserted, negated};

#[derive(PartialEq, Clone, Copy)]
enum Signal {
    Yes,
    No,
    Mention,
    Uncertain,
}

pub(super) struct Clause<'a> {
    raw: &'a str,
    words: String,
    pending: bool,
    readme: bool,
    at: i64,
}

// 英文按完整词匹配，中英文交界也算词边界。保留原句供展示。
fn normalize(raw: &str) -> String {
    let mut words = String::from(" ");
    let mut previous = None;
    for c in raw.chars() {
        let word = c.is_alphanumeric() || c == '_';
        let ascii = c.is_ascii();
        if previous.is_some_and(|prev| !word || ascii != prev) {
            words.push(' ')
        }
        previous = word.then_some(ascii);
        if word {
            words.push(c.to_ascii_lowercase())
        }
    }
    if previous.is_some() {
        words.push(' ')
    }
    words
}

// 转折后的否定只限定后半句，例如“支持 Windows 但不支持 Linux”。
fn contrast(line: &str) -> Vec<&str> {
    let mut last = 0;
    let mut parts = Vec::new();
    for (i, c) in line.char_indices() {
        let split = match c {
            '但' | '却' => true,
            'b' | 'B' => {
                line.get(i..i + 4)
                    .is_some_and(|s| s.eq_ignore_ascii_case("but "))
                    && line[..i].ends_with(' ')
            }
            _ => false,
        };
        if split {
            parts.push(&line[last..i]);
            last = i;
        }
    }
    parts.push(&line[last..]);
    parts
}
pub(super) fn sources<'a>(row: &'a Project, doc: Option<&'a (String, i64)>) -> Vec<Clause<'a>> {
    let mut clauses = Vec::new();
    let mut add = |text: &'a str, readme, at| {
        let mut fence = None;
        let mut task_indent = None;
        for line in text.lines().take(2400) {
            let clean = line.trim_start();
            if readme {
                if let Some(marker) = fence {
                    if clean.starts_with(marker) {
                        fence = None
                    }
                    continue;
                }
                if let Some(marker) = ["```", "~~~"].into_iter().find(|m| clean.starts_with(m)) {
                    fence = Some(marker);
                    continue;
                }
            }
            if line.len() > 1600 {
                continue;
            }
            let pending = scope::pending_task(line, &mut task_indent);
            // 待办保留原行，避免把编号后的正文、逗号后的要求误当成独立事实。
            if pending {
                let raw = line.trim();
                if raw.chars().count() <= 240 {
                    clauses.push(Clause {
                        raw,
                        words: normalize(raw),
                        pending,
                        readme,
                        at,
                    });
                }
                continue;
            }
            for part in line
                .split_inclusive(['.', '。', '!', '！', '?', '？', ';', '；', ',', '，'])
                .flat_map(contrast)
            {
                let raw = part.trim();
                if raw.is_empty() || raw.chars().count() > 240 {
                    continue;
                }
                let words = normalize(raw);
                if words.len() > 1 {
                    clauses.push(Clause {
                        raw,
                        words,
                        pending,
                        readme,
                        at,
                    })
                }
            }
        }
    };
    if let Some(desc) = row.description.as_deref() {
        add(desc, false, row.fetched_at)
    }
    if let Some((text, at)) = doc {
        add(text, true, *at)
    }
    clauses
}

fn any(s: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| s.contains(p))
}
fn tentative(s: &str) -> bool {
    any(
        s,
        &[
            " planned ",
            " plan ",
            " plans ",
            " planning ",
            " future ",
            " roadmap ",
            " will ",
            " soon ",
            " upcoming ",
            " coming ",
            " would ",
            " could ",
            " might ",
            " maybe ",
            " may ",
            " experimental ",
            " proposed ",
            " requested ",
            " intend ",
            " hope ",
            " considering ",
            " todo ",
            " if ",
            " wish ",
            " aim ",
            "计划",
            "打算",
            "将来",
            "未来",
            "拟支持",
            "预计",
            "即将",
            "将支持",
            "可能",
            "考虑",
            "实验性",
            "希望",
            "待支持",
            "有望",
        ],
    )
}
fn gui(s: &str) -> Option<Signal> {
    if asserted(
        s,
        &[
            " cli only ",
            " command line only ",
            " terminal only ",
            "仅命令行",
            "纯命令行",
            "仅支持命令行",
        ],
    ) {
        return Some(Signal::No);
    }
    let names = &[
        " gui ",
        " graphical user interface ",
        " desktop app ",
        " desktop application ",
        "图形界面",
        "图形用户界面",
        "桌面应用",
    ];
    if !any(s, names) {
        return None;
    }
    if negated(s, names) {
        return Some(Signal::No);
    }
    let yes = any(
        s,
        &[
            " has a gui ",
            " has gui ",
            " with a gui ",
            " with gui ",
            " includes a gui ",
            " includes gui ",
            " offers a gui ",
            " provides a gui ",
            " supports gui ",
            " features a gui ",
            " a gui for ",
            " gui is available ",
            " gui is supported ",
            " gui available ",
            " gui support is available ",
            " has a graphical user interface ",
            " includes a graphical user interface ",
            " with a graphical user interface ",
            " with graphical user interface ",
            " is a desktop app ",
            " provides a desktop application ",
            "有图形界面",
            "提供图形界面",
            "支持图形界面",
            "带图形界面",
            "内置图形界面",
            "提供图形用户界面",
            "提供桌面应用",
            "支持桌面应用",
            "提供 gui ",
            "有 gui ",
            "支持 gui ",
        ],
    );
    Some(if yes { Signal::Yes } else { Signal::Mention })
}
fn offline(s: &str) -> Option<Signal> {
    let names = &[" offline ", "离线"];
    if negated(s, names)
        || negated(
            s,
            &[" without internet ", " without an internet connection "],
        )
    {
        return Some(Signal::No);
    }
    if let Some(required) = scope::needs_internet(s) {
        return Some(if required { Signal::No } else { Signal::Yes });
    }
    if any(
        s,
        &[
            "无需联网",
            "无需网络",
            "不需要联网",
            "不需要网络",
            " does not require internet ",
            " works without an internet connection ",
            " works without internet ",
            " runs without internet ",
        ],
    ) {
        return Some(Signal::Yes);
    }
    if asserted(
        s,
        &[
            " cloud only ",
            " paid api only ",
            " requires internet ",
            " requires an internet connection ",
            " requires a permanent connection ",
            " connection is required ",
            " must be online ",
            " online only ",
            "仅云端",
            "需要联网",
            "需要持续联网",
            "必须联网",
            "要求联网",
            "依赖网络",
            "必须在线",
            "仅限在线",
            "只能在线",
            "仅支持在线",
            "需要网络连接",
            "需要互联网",
        ],
    ) {
        return Some(Signal::No);
    }
    if !any(s, names) {
        return None;
    }
    let yes = any(
        s,
        &[
            " works offline ",
            " runs offline ",
            " can run offline ",
            " can work offline ",
            " fully offline ",
            " offline first ",
            " supports offline ",
            " works fully offline ",
            " offline mode is supported ",
            " offline mode is available ",
            " offline mode works ",
            "离线运行",
            "完全离线",
            "离线可用",
            "支持离线",
            "离线使用",
        ],
    );
    Some(if yes { Signal::Yes } else { Signal::Mention })
}

struct Platform {
    names: Vec<String>,
}
impl Platform {
    fn new(target: &str) -> Self {
        let aliases: &[&str] = match target {
            "macos" => &["macos", "mac os x", "mac os"],
            "x64" => &["x64", "amd64", "x86_64"],
            "arm64" => &["arm64", "aarch64"],
            _ => &[target],
        };
        Self {
            names: aliases.iter().map(|n| format!(" {n} ")).collect(),
        }
    }
    fn check(&self, s: &str) -> Option<Signal> {
        let mut state = None;
        for name in &self.names {
            for (i, _) in s.match_indices(name) {
                let before = &s[..i];
                let after = &s[i + name.len()..];
                if scope::denied(before, after) {
                    return Some(Signal::No);
                }
                let yes = [
                    " runs on",
                    " works on",
                    " available for",
                    " available on",
                    " compatible with",
                    " supports",
                    " supports both",
                    " built for",
                    " runs natively on",
                    " supports running on",
                    " tested on",
                    "支持",
                    "适用于",
                    "兼容",
                    "可以运行在",
                    "可运行于",
                ]
                .iter()
                .any(|v| before.ends_with(v))
                    || [
                        "is supported ",
                        "is available ",
                        "support is available ",
                        "support is included ",
                        "supported ",
                        "已支持",
                        "可用",
                    ]
                    .iter()
                    .any(|v| after.starts_with(v))
                    || (before.ends_with('在') && after.starts_with("上运行"));
                if yes {
                    return Some(Signal::Yes);
                }
                state = Some(Signal::Mention)
            }
        }
        state
    }
}

pub(super) enum Claim<'a> {
    Gui,
    Offline,
    Target(&'a str),
    Exclude(&'a str),
}
impl Claim<'_> {
    fn signal(&self, s: &str, platform: Option<&Platform>) -> Option<Signal> {
        match self {
            Self::Gui => gui(s),
            Self::Offline => offline(s),
            Self::Target(_) => platform?.check(s),
            Self::Exclude("cli-only") => gui(s),
            Self::Exclude("cloud-paid-only") => offline(s),
            Self::Exclude("api-only") if asserted(s, &[" api only ", "纯接口", "仅提供接口"]) => {
                Some(Signal::No)
            }
            Self::Exclude("api-only") => {
                gui(s).map(|v| if v == Signal::Yes { v } else { Signal::Mention })
            }
            Self::Exclude(term) => {
                let phrase = normalize(term);
                let mut result = None;
                for (i, _) in s.match_indices(&phrase) {
                    let before = &s[..i];
                    let after = &s[i + phrase.len()..];
                    if scope::excluded_property(before, after, term) {
                        return Some(Signal::No);
                    }
                    result = Some(Signal::Mention);
                }
                result
            }
        }
    }
}

pub(super) fn check(
    row: &Project,
    clauses: &[Clause<'_>],
    key: &str,
    claim: Claim<'_>,
    unknown: &str,
) -> Check {
    let platform = if let Claim::Target(name) = claim {
        Some(Platform::new(name))
    } else {
        None
    };
    let (mut yes, mut no, mut unclear, mut mention) = (None, None, None, None);
    let mut task = None;
    for clause in clauses {
        let s = &clause.words;
        let Some(mut signal) = claim.signal(s, platform.as_ref()) else {
            continue;
        };
        if clause.pending {
            task.get_or_insert(clause);
            continue;
        }
        if clause.raw.ends_with(['?', '？']) || tentative(s) {
            signal = Signal::Uncertain
        }
        let target = match signal {
            Signal::Yes => &mut yes,
            Signal::No => &mut no,
            Signal::Uncertain => &mut unclear,
            Signal::Mention => &mut mention,
        };
        if target.is_none() {
            *target = Some(clause)
        }
    }
    let (state, source, reason) = match (yes, no, unclear) {
        (Some(_), Some(n), _) => (MAYBE, Some(n), "公开说法不一致，需确认。"),
        (_, Some(n), _) => (NO, Some(n), ""),
        (_, _, Some(u)) => (MAYBE, Some(u), "尚不能确认当前支持。"),
        (Some(y), _, _) => (YES, Some(y), ""),
        _ if task.is_some() => (MAYBE, task, "待办事项尚未完成。"),
        _ => (MAYBE, mention, "仅有提及，尚未核实。"),
    };
    // 无有效断言也保留本次实际查过的来源和时间，避免引导读者到无关字段。
    let inspected = source.or_else(|| clauses.iter().find(|c| c.readme));
    let readme = inspected.is_some_and(|c| c.readme);
    Check {
        key: key.into(),
        state: state.into(),
        line: source.map_or_else(
            || unknown.to_owned(),
            |c| {
                format!(
                    "{reason}{}提及：「{}」",
                    if c.readme {
                        "项目说明"
                    } else {
                        "项目简介"
                    },
                    c.raw
                )
            },
        ),
        href: if readme {
            format!("{}#readme", row.html_url)
        } else {
            row.html_url.clone()
        },
        checked_at: inspected.map_or(row.fetched_at, |c| c.at),
        os: None,
        arch: None,
        tag: None,
    }
}
