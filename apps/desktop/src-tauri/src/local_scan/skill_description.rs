//! 仅识别约定的英文触发语。ASCII 大小写转换不改变原文的字节偏移。
const TAILS: &[&str] = &[
    ". use this skill ",
    ". use when ",
    ". use whenever ",
    ". trigger when",
    ". trigger whenever",
    "。use this skill ",
    "。use when ",
    "。use whenever ",
    "。trigger when",
];
const PREFIXES: &[&str] = &[
    "use this skill whenever the user wants to",
    "use this skill when the user wants to",
    "use this skill whenever the user asks to",
    "use this skill when the user asks to",
    "use this skill whenever the user needs to",
    "use this skill when the user needs to",
    "use this skill whenever you need to",
    "use this skill when you need to",
    "use this skill when asked to",
    "use this skill whenever",
    "use this skill when",
    "use this skill for",
    "use this skill to",
    "use whenever the user wants to",
    "use when the user wants to",
    "use when the user asks to",
    "use when the user needs to",
    "use when you need to",
    "use when asked to",
    "use whenever",
    "use when",
    "use to",
    "trigger whenever the user wants to",
    "trigger when the user wants to",
    "trigger whenever",
    "trigger when",
];

fn substantial(s: &str) -> bool {
    s.chars().filter(|c| !c.is_whitespace()).take(8).count() == 8
}

fn separator(c: char) -> bool {
    c.is_whitespace() || matches!(c, ':' | '：' | '-' | '—' | ',' | '，')
}

fn marker(s: &str, choices: &[&str]) -> Option<(usize, usize)> {
    s.char_indices().find_map(|(i, _)| {
        choices
            .iter()
            .find(|m| s[i..].starts_with(**m))
            .map(|m| (i, i + m.len()))
    })
}

pub(super) fn clean_skill_description(line: &str) -> String {
    let folded = line.to_ascii_lowercase();
    if let Some((start, end)) = marker(&folded, TAILS) {
        let head = line[..start].trim();
        if substantial(head) {
            return head.to_owned();
        }
        let tail = line[end..].trim_start_matches(separator);
        if !head.is_empty() && !tail.is_empty() {
            return format!("{head}：{tail}");
        }
    }
    let action = (folded.starts_with("when you need ")
        || folded.starts_with("use this skill any time "))
    .then(|| marker(&folded, &[". use it to ", ". this includes: "]))
    .flatten()
    .map(|(_, end)| end);
    let offset = action.or_else(|| {
        PREFIXES
            .iter()
            .filter(|prefix| {
                folded
                    .strip_prefix(**prefix)
                    .and_then(|suffix| suffix.chars().next())
                    .is_some_and(separator)
            })
            .map(|p| p.len())
            .max()
    });
    let Some(start) = offset else {
        return line.to_owned();
    };
    let rest = line[start..].trim_start_matches(separator);
    if !substantial(rest) {
        return line.to_owned();
    }
    let mut clean = rest.to_owned();
    if let Some(first) = clean.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn b2_skill_locked_examples() {
        for (source,expected) in [
("Use this skill whenever the user wants to create, edit, or inspect Word (.docx) files.","Create, edit, or inspect Word (.docx) files."),
("Use when 查询或修改钉钉听记摘要、完整逐字稿或行动项","查询或修改钉钉听记摘要、完整逐字稿或行动项"),
("钉钉 AI 听记。Use when 查询或修改听记摘要、完整逐字稿或行动项","钉钉 AI 听记：查询或修改听记摘要、完整逐字稿或行动项"),
("Create, analyze, and modify Office documents using officecli. Use when the user wants to edit files.","Create, analyze, and modify Office documents using officecli"),
("When you need a browser, read this Skill by default. Use it to open websites, fill forms, and take screenshots.","Open websites, fill forms, and take screenshots."),
("Use to go","Use to go"),
("AI 绘图","AI 绘图"), ("Draws pictures","Draws pictures"),
        ("Use to test","Use to test"),("use toolbox for browser","use toolbox for browser"),
        ("Use this skill any time needed. This includes: archive a notebook", "Archive a notebook"),
        ("Use when：—🖼处理中文文档和多语言图像","🖼处理中文文档和多语言图像"),
        ("USe WHENEVER the user wants to—edit audio files","Edit audio files"),
        ]{assert_eq!(clean_skill_description(source),expected,"{source}");}
        for p in PREFIXES {
            assert_eq!(
                clean_skill_description(&format!("{}，record a meeting", p.to_ascii_uppercase())),
                "Record a meeting"
            );
        }
        for t in TAILS {
            assert_eq!(
                clean_skill_description(&format!("管理日常使用的文档{t} some trigger")),
                "管理日常使用的文档"
            );
        }
    }

    #[test]
    fn b2_skill_file_cleaned_before_truncation() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("memo");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!(
                "---\nname: memo\ndescription: >\n  Use when you need to {}\n  second line\n---\n",
                "😀".repeat(91)
            ),
        )
        .unwrap();
        let row = super::super::read_skill(&dir, tmp.path()).unwrap();
        assert!(row.one_liner.starts_with("😀😀") && row.one_liner.ends_with('…'));
        assert_eq!(
            row.one_liner,
            format!("{}…", "😀".repeat(super::super::ONE_LINER_MAX_CHARS))
        );
    }
}
